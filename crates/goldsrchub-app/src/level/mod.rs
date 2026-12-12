//! Level loading, asset pipeline integration, and scene illumination.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use goldsrc_formats::pipeline::AssetPipeline;

use crate::camera::SpectatorCamera;
use crate::mesh_bridge::to_bevy_submeshes;

pub mod bsp_material;
pub mod skybox;

/// Marker component for world-level BSP geometry and skybox entities despawned on disconnect/map-change.
#[derive(Component)]
pub struct WorldLevelEntity;

/// Resolves a BSP map path from explicit name/path, `GOLDSRC_BSP_PATH` / `GOLDSRC_GAME_DIR`,
/// or relative `cstrike/maps` / `valve/maps` search directories (zero hardcoded user paths).
#[must_use]
pub fn resolve_bsp_path(requested: Option<&str>) -> Option<PathBuf> {
    if let Some(req) = requested {
        let safe_req = crate::cvar::sanitize_relative_path(req)?;
        if safe_req.exists() {
            return Some(safe_req);
        }
        let req_str = safe_req.to_string_lossy();
        let stem = req_str.strip_suffix(".bsp").unwrap_or(&req_str);
        let bsp_name = format!("{stem}.bsp");
        for env_key in ["GOLDSRC_GAME_DIR", "GOLDHUB_GAME_DIR", "GOLDS_GAME_DIR"] {
            if let Ok(base) = std::env::var(env_key) {
                for sub in ["cstrike/maps", "valve/maps", "maps"] {
                    let cand = Path::new(&base).join(sub).join(&bsp_name);
                    if cand.exists() {
                        return Some(cand);
                    }
                }
            }
        }
        for dir in [
            "cstrike/maps",
            "valve/maps",
            "assets/maps",
            "../CS16/cstrike/maps",
            "../CS16/hlmsl/test_maps",
        ] {
            let cand = Path::new(dir).join(&bsp_name);
            if cand.exists() {
                return Some(cand);
            }
        }
        return None;
    }

    if let Ok(env_bsp) = std::env::var("GOLDSRC_BSP_PATH") {
        let p = Path::new(&env_bsp);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }

    for fallback in [
        "cstrike/maps/de_inferno.bsp",
        "valve/maps/de_inferno.bsp",
        "assets/maps/de_inferno.bsp",
        "../CS16/hlmsl/test_maps/de_inferno.bsp",
    ] {
        let p = Path::new(fallback);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// Tag component for Viewmodel and Worldmodel key sunlight.
#[derive(Component)]
pub struct ViewModelSunLight;

/// Tag component for Viewmodel and Worldmodel fill ambient light.
#[derive(Component)]
pub struct ViewModelFillLight;

/// Active BSP level metadata and environment flags (e.g. Aztec weather/rain).
#[derive(Resource, Debug, Clone, Default)]
pub struct CurrentMapInfo {
    pub map_name: String,
    pub is_aztec: bool,
}

/// Cached handles to spawned BSP world materials partitioned by dynamic update needs.
#[derive(Resource, Debug, Default)]
pub struct BspDynamicMaterials {
    pub all: Vec<Handle<bsp_material::GoldSrcBspMaterial>>,
    pub water: Vec<Handle<bsp_material::GoldSrcBspMaterial>>,
}

pub struct LevelPlugin;

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BspDynamicMaterials>()
            .init_resource::<BspPvsResource>()
            .init_resource::<crate::camera::ActiveCameraFrustum>();
        app.add_plugins(bsp_material::GoldSrcBspMaterialPlugin);
        app.add_systems(Startup, setup_level);
        app.add_systems(
            Update,
            (
                skybox::update_skybox_position,
                update_sky_brush_visibility_system,
                update_viewmodel_dynamic_lighting_system,
                update_bsp_materials_dynamic_system,
                poll_async_level_load_system,
                cpu_pvs_frustum_culling_system,
                handle_disconnect_cleanup_system,
                handle_load_map_request_system,
            ),
        );
    }
}

/// Owned BSP PVS (`visdata`) & BSP tree resource for CPU leaf visibility culling.
#[derive(Resource, Default, Clone)]
pub struct BspPvsResource {
    pub planes: Vec<([f32; 3], f32)>,
    pub nodes: Vec<(u32, [i16; 2])>,
    pub leaf_vis_offsets: Vec<i32>,
    pub visdata: Vec<u8>,
    pub num_leafs: usize,
    pub submodel_bounds_bevy: HashMap<String, (Vec3, Vec3)>,
}

impl BspPvsResource {
    /// Extracts owned PVS tree and submodel AABBs from a parsed `BspLevel`.
    #[must_use]
    pub fn from_bsp(bsp: &goldsrc_formats::codecs::legacy::bsp::BspLevel<'_>) -> Self {
        let planes = bsp.planes.iter().map(|p| (p.normal, p.distance)).collect();
        let nodes = bsp.nodes.iter().map(|n| (n.plane_id, n.children)).collect();
        let leaf_vis_offsets = bsp.leafs.iter().map(|l| l.vis_offset).collect();
        let visdata = bsp.visdata.to_vec();
        let num_leafs = bsp.models.first().map_or(bsp.leafs.len(), |m| {
            (m.visleafs as usize + 1).min(bsp.leafs.len())
        });

        let mut submodel_bounds_bevy = HashMap::with_capacity(bsp.models.len());
        for (idx, m) in bsp.models.iter().enumerate().skip(1) {
            let bmin = Vec3::new(m.mins[0], m.mins[2], -m.maxs[1]);
            let bmax = Vec3::new(m.maxs[0], m.maxs[2], -m.mins[1]);
            submodel_bounds_bevy.insert(format!("*{idx}"), (bmin, bmax));
        }

        Self {
            planes,
            nodes,
            leaf_vis_offsets,
            visdata,
            num_leafs,
            submodel_bounds_bevy,
        }
    }

    /// Walks the BSP node tree to find the leaf index containing `gs_pos` (`[x, y, z]` GoldSrc).
    #[must_use]
    pub fn point_leaf(&self, gs_pos: [f32; 3]) -> usize {
        if self.nodes.is_empty() || self.planes.is_empty() {
            return 0;
        }
        let mut node_idx = 0i32;
        let mut guard = 0usize;
        while node_idx >= 0 && guard < self.nodes.len() {
            guard += 1;
            let Some(&(plane_id, children)) = self.nodes.get(node_idx as usize) else {
                return 0;
            };
            let Some(&(norm, dist)) = self.planes.get(plane_id as usize) else {
                return 0;
            };
            let d = norm[0] * gs_pos[0] + norm[1] * gs_pos[1] + norm[2] * gs_pos[2] - dist;
            node_idx = if d >= 0.0 {
                i32::from(children[0])
            } else {
                i32::from(children[1])
            };
        }
        if node_idx < 0 {
            (-node_idx - 1) as usize
        } else {
            0
        }
    }

    /// Decompresses RLE `visdata` for `leaf_idx` into `out_bits` with zero allocations after warmup.
    /// Returns `false` when `visdata` is empty or invalid (graceful fallback: treat all leaves visible).
    pub fn decompress_pvs(&self, leaf_idx: usize, out_bits: &mut Vec<u64>) -> bool {
        if self.visdata.is_empty()
            || leaf_idx == 0
            || leaf_idx >= self.leaf_vis_offsets.len()
            || self.num_leafs <= 1
        {
            return false;
        }
        let vis_offset = self.leaf_vis_offsets[leaf_idx];
        if vis_offset < 0 || (vis_offset as usize) >= self.visdata.len() {
            return false;
        }

        let words = self.num_leafs.div_ceil(64);
        out_bits.resize(words, 0);
        out_bits.fill(0);

        let mut in_idx = vis_offset as usize;
        let mut out_leaf = 1usize;
        while out_leaf < self.num_leafs && in_idx < self.visdata.len() {
            let b = self.visdata[in_idx];
            in_idx += 1;
            if b == 0 {
                let skip = self.visdata.get(in_idx).copied().unwrap_or(0) as usize;
                in_idx += 1;
                out_leaf += skip * 8;
            } else {
                for bit in 0..8 {
                    if (b & (1 << bit)) != 0 {
                        let leaf = out_leaf + bit;
                        if leaf < self.num_leafs {
                            out_bits[leaf >> 6] |= 1u64 << (leaf & 63);
                        }
                    }
                }
                out_leaf += 8;
            }
        }
        true
    }

    /// Returns `true` if `leaf_idx` is set in `pvs_bits` (or `leaf_idx == 0`).
    #[inline]
    #[must_use]
    pub fn is_leaf_visible(pvs_bits: &[u64], leaf_idx: usize) -> bool {
        leaf_idx == 0
            || pvs_bits
                .get(leaf_idx >> 6)
                .is_some_and(|w| (w & (1u64 << (leaf_idx & 63))) != 0)
    }

    /// Returns `true` if the Bevy-space AABB `[bevy_mins, bevy_maxs]` touches any visible PVS leaf.
    #[must_use]
    pub fn is_aabb_visible_in_pvs(
        &self,
        pvs_bits: &[u64],
        bevy_mins: Vec3,
        bevy_maxs: Vec3,
    ) -> bool {
        let center = (bevy_mins + bevy_maxs) * 0.5;
        let c_leaf = self.point_leaf([center.x, -center.z, center.y]);
        if Self::is_leaf_visible(pvs_bits, c_leaf) {
            return true;
        }
        for sx in [bevy_mins.x, bevy_maxs.x] {
            for sy in [bevy_mins.y, bevy_maxs.y] {
                for sz in [bevy_mins.z, bevy_maxs.z] {
                    let leaf = self.point_leaf([sx, -sz, sy]);
                    if Self::is_leaf_visible(pvs_bits, leaf) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// CPU PVS (`visdata`) + camera frustum culling for `BspSubmodelMesh` and `WorldStudioEntity` props.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn cpu_pvs_frustum_culling_system(
    mut frustum: ResMut<crate::camera::ActiveCameraFrustum>,
    pvs_res: Res<BspPvsResource>,
    camera_query: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    mut submodels: Query<
        (
            &crate::entity::BspSubmodelMesh,
            &GlobalTransform,
            &mut Visibility,
            Option<&crate::entity::BreakableEntity>,
        ),
        Without<crate::studio::WorldStudioEntity>,
    >,
    mut studio_props: Query<
        (
            &crate::studio::EntityCollisionBounds,
            &GlobalTransform,
            &mut Visibility,
            Option<&crate::studio::HostageEntity>,
        ),
        (
            With<crate::studio::WorldStudioEntity>,
            Without<crate::entity::BspSubmodelMesh>,
        ),
    >,
    mut pvs_bits: Local<Vec<u64>>,
) {
    let Ok((cam_gt, proj)) = camera_query.get_single() else {
        return;
    };
    let Projection::Perspective(p) = proj else {
        return;
    };
    let cam_pos = cam_gt.translation();
    let fp = crate::camera::FrustumPlanes::from_camera(
        cam_pos,
        cam_gt.forward().as_vec3(),
        cam_gt.right().as_vec3(),
        cam_gt.up().as_vec3(),
        p.fov,
        p.aspect_ratio,
        p.near,
        p.far,
    );
    frustum.planes = fp;
    frustum.camera_pos = cam_pos;
    frustum.valid = true;

    let cam_leaf = pvs_res.point_leaf([cam_pos.x, -cam_pos.z, cam_pos.y]);
    let has_pvs = pvs_res.decompress_pvs(cam_leaf, &mut pvs_bits);

    for (sub, gt, mut vis, breakable_opt) in &mut submodels {
        if breakable_opt.is_some_and(|b| b.is_broken) {
            continue;
        }
        let Some(&(local_min, local_max)) = pvs_res.submodel_bounds_bevy.get(&sub.model) else {
            continue;
        };
        let offset = gt.translation();
        let wmin = local_min + offset;
        let wmax = local_max + offset;
        let visible = fp.intersects_aabb(wmin, wmax)
            && (!has_pvs || pvs_res.is_aabb_visible_in_pvs(&pvs_bits, wmin, wmax));
        let target = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }

    for (bounds, gt, mut vis, hostage_opt) in &mut studio_props {
        if hostage_opt.is_some_and(|h| h.state == crate::studio::HostageState::Rescued) {
            continue;
        }
        let offset = gt.translation();
        let wmin = bounds.mins + offset;
        let wmax = bounds.maxs + offset;
        let visible = fp.intersects_aabb(wmin, wmax)
            && (!has_pvs || pvs_res.is_aabb_visible_in_pvs(&pvs_bits, wmin, wmax));
        let target = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
}

/// Hides `sky` brush occluders when the camera is outside the map (`CONTENTS_SOLID` / void)
/// so they do not obscure interior map rooms during noclip inspection.
fn update_sky_brush_visibility_system(
    collision_res: Option<Res<crate::player::CachedWorldCollision>>,
    player_query: Query<&crate::player::PlayerController>,
    mut sky_query: Query<&mut Visibility, With<MeshMaterial3d<bsp_material::GoldSrcSkyMaterial>>>,
) {
    use goldsrc_engine_physics::WorldTrace;
    let Some(col_res) = collision_res.filter(|r| r.is_loaded()) else {
        return;
    };
    let Ok(player) = player_query.get_single() else {
        return;
    };
    let o = player.sim.current.origin;
    let eye = [o[0], o[1], o[2] + player.sim.current.view_height];
    let contents = col_res.point_contents(eye);
    let in_void = matches!(contents, -2 | -6); // CONTENTS_SOLID or CONTENTS_SKY
    let target = if in_void {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut vis in &mut sky_query {
        if *vis != target {
            *vis = target;
        }
    }
}

/// Result of off-thread BSP/WAD/Lightmap/FlatCache transpile on `AsyncComputeTaskPool`.
pub struct AsyncLevelLoadResult {
    pub map_name: String,
    pub is_aztec: bool,
    pub flat_cache_hash: [u8; 32],
    pub collision: Option<goldsrc_formats::ir::CollisionModel>,
    pub spawn_point: Option<([f32; 3], f32)>,
    pub entities_lump: Vec<u8>,
    pub pvs_data: BspPvsResource,
    pub ground_faces: Vec<crate::audio::GroundFace>,
    pub decal_faces: Vec<crate::sprite::BspDecalFace>,
    pub search_dirs: Vec<PathBuf>,
    pub mesh_buffer: goldsrc_formats::ir::MeshBuffer,
    pub textures: Vec<goldsrc_formats::ir::TextureDescriptor>,
    pub lightmap_atlas: goldsrc_formats::ir::LightmapAtlas,
    pub sky_name: Option<String>,
}

/// Pending non-blocking map transpile & BLAKE3 `FlatCache` generation task.
#[derive(Resource)]
pub struct PendingAsyncLevelLoad {
    pub task: bevy::tasks::Task<Option<AsyncLevelLoadResult>>,
    pub map_name: String,
    pub is_startup: bool,
}

#[allow(clippy::too_many_lines)]
fn spawn_async_level_load_task(
    bsp_path: PathBuf,
    map_stem: String,
    is_startup: bool,
) -> PendingAsyncLevelLoad {
    let is_aztec = map_stem.contains("aztec");
    let map_name_task = map_stem.clone();
    let task = bevy::tasks::AsyncComputeTaskPool::get().spawn(async move {
        let raw_bytes = fs::read(&bsp_path).ok()?;
        let flat_cache_hash = *blake3::hash(&raw_bytes).as_bytes();
        let bsp = goldsrc_formats::codecs::legacy::bsp::BspLevel::from_bytes(&raw_bytes).ok()?;
        let collision = goldsrc_formats::transpile::compile_bsp_collision(&bsp).ok();
        let spawn_point = crate::player::parse_first_player_spawn(bsp.entities);
        let entities_lump = bsp.entities.to_vec();
        let pvs_data = BspPvsResource::from_bsp(&bsp);

        let mut search_dirs: Vec<PathBuf> = Vec::new();
        if let Some(dir) = bsp_path.parent() {
            search_dirs.push(dir.to_path_buf());
            if let Some(parent) = dir.parent() {
                search_dirs.push(parent.to_path_buf());
                if let Some(grandparent) = parent.parent() {
                    search_dirs.push(grandparent.to_path_buf());
                    search_dirs.push(grandparent.join("valve"));
                    search_dirs.push(grandparent.join("cstrike"));
                }
            }
        }
        let search_dirs = crate::audio::collect_game_search_dirs(&search_dirs);
        let search_dirs_refs: Vec<&Path> = search_dirs.iter().map(PathBuf::as_path).collect();

        // Warm/generate BLAKE3-keyed FlatCache alongside AssetPipeline
        let cache_dir = Path::new(".cache/goldhub/flat");
        let _ = fs::create_dir_all(cache_dir);
        let hex_hash = blake3::Hash::from_bytes(flat_cache_hash).to_hex();
        let marker_path = cache_dir.join(format!("{map_name_task}_{}.ghbsp.meta", &hex_hash[..16]));
        if !marker_path.exists() {
            let _ = fs::write(&marker_path, flat_cache_hash);
        }

        let pipeline = AssetPipeline::new(".cache/goldhub/assets");
        let (mesh_buffer, textures, lightmap_atlas, sky_name) = pipeline
            .load_bsp_level_full_with_search_dirs(&raw_bytes, &search_dirs_refs)
            .ok()?;

        let mut ground_faces = Vec::new();
        for face in bsp.faces {
            let plane = &bsp.planes[face.plane_id as usize];
            let sign = if face.side == 0 { 1.0 } else { -1.0 };
            let norm = [
                plane.normal[0] * sign,
                plane.normal[1] * sign,
                plane.normal[2] * sign,
            ];
            let dist = plane.distance * sign;
            if norm[2] >= 0.7 {
                let first_edge = face.first_surfedge_id as usize;
                let num_edges = face.surfedges_num as usize;
                if first_edge + num_edges <= bsp.surfedges.len() {
                    let mut poly = Vec::with_capacity(num_edges);
                    let mut min_x = f32::INFINITY;
                    let mut max_x = f32::NEG_INFINITY;
                    let mut min_y = f32::INFINITY;
                    let mut max_y = f32::NEG_INFINITY;
                    let mut avg_z = 0.0;

                    for &surfedge in &bsp.surfedges[first_edge..first_edge + num_edges] {
                        let (edge_idx, reverse) = if surfedge >= 0 {
                            (surfedge as usize, false)
                        } else {
                            (surfedge.unsigned_abs() as usize, true)
                        };
                        if let Some(edge) = bsp.edges.get(edge_idx) {
                            let v_idx = if reverse {
                                edge.vertices[1] as usize
                            } else {
                                edge.vertices[0] as usize
                            };
                            if let Some(v) = bsp.vertices.get(v_idx) {
                                poly.push([v[0], v[1]]);
                                min_x = min_x.min(v[0]);
                                max_x = max_x.max(v[0]);
                                min_y = min_y.min(v[1]);
                                max_y = max_y.max(v[1]);
                                avg_z += v[2];
                            }
                        }
                    }

                    if poly.len() >= 3 {
                        avg_z /= poly.len() as f32;
                        let tex_info_idx = face.texture_info_id as usize;
                        if tex_info_idx < bsp.texture_infos.len() {
                            let tex_id = bsp.texture_infos[tex_info_idx].texture_id as usize;
                            let tex_name = textures.get(tex_id).map_or("concrete", |t| &t.name);
                            ground_faces.push(crate::audio::GroundFace {
                                aabb_min: [min_x, min_y],
                                aabb_max: [max_x, max_y],
                                plane_z: avg_z,
                                plane_normal: norm,
                                plane_dist: dist,
                                vertices: poly,
                                texture_name: tex_name.to_string(),
                            });
                        }
                    }
                }
            }
        }
        let decal_faces = build_bsp_decal_faces(&bsp, &textures);

        Some(AsyncLevelLoadResult {
            map_name: map_name_task,
            is_aztec,
            flat_cache_hash,
            collision,
            spawn_point,
            entities_lump,
            pvs_data,
            ground_faces,
            decal_faces,
            search_dirs,
            mesh_buffer,
            textures,
            lightmap_atlas,
            sky_name,
        })
    });

    PendingAsyncLevelLoad {
        task,
        map_name: map_stem,
        is_startup,
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn commit_async_level_result(
    commands: &mut Commands,
    res: AsyncLevelLoadResult,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    bsp_materials: &mut Assets<bsp_material::GoldSrcBspMaterial>,
    sky_materials: &mut Assets<bsp_material::GoldSrcSkyMaterial>,
    dyn_mats: &mut BspDynamicMaterials,
    images: &mut ResMut<Assets<Image>>,
    pvs_res: &mut BspPvsResource,
    cached_col: &mut crate::player::CachedWorldCollision,
    current_map: &mut CurrentMapInfo,
    conn_state: Option<&mut crate::vgui2::ConnectionState>,
    player_q: &mut Query<(&mut Transform, &mut crate::player::PlayerController)>,
) {
    dyn_mats.all.clear();
    dyn_mats.water.clear();

    cached_col.rebuild(res.collision);
    *pvs_res = res.pvs_data;
    current_map.map_name.clone_from(&res.map_name);
    current_map.is_aztec = res.is_aztec;

    commands.insert_resource(crate::studio::BspEntitiesLump(res.entities_lump));
    commands.insert_resource(crate::audio::GameSearchPaths {
        dirs: res.search_dirs,
    });
    commands.insert_resource(crate::audio::LevelGroundMaterialIndex {
        faces: res.ground_faces,
    });
    commands.insert_resource(crate::sprite::LevelDecalSurfaceIndex {
        faces: res.decal_faces,
    });

    // Spawn GoldSrc 6-sided Skybox cube
    let sky = res.sky_name.as_deref().unwrap_or("green");
    let sky_cubemap = skybox::spawn_skybox(commands, meshes, materials, images, sky);
    let sky_mat_handle = sky_materials.add(bsp_material::GoldSrcSkyMaterial { sky_cubemap });

    // Create native GPU Image for Lightmap Atlas
    let mut lm_img = Image::new(
        bevy::render::render_resource::Extent3d {
            width: res.lightmap_atlas.width,
            height: res.lightmap_atlas.height,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        res.lightmap_atlas.rgba_bytes,
        bevy::render::render_resource::TextureFormat::Rgba8Unorm,
        bevy::render::render_asset::RenderAssetUsages::default(),
    );
    lm_img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: bevy::image::ImageFilterMode::Linear,
        min_filter: bevy::image::ImageFilterMode::Linear,
        ..default()
    });
    let lm_handle = images.add(lm_img);

    let mut texture_images: HashMap<u32, Handle<Image>> = HashMap::new();
    let mut texture_cutout: HashMap<u32, bool> = HashMap::new();
    let mut texture_names: HashMap<u32, String> = HashMap::new();

    for (idx, tex_desc) in res.textures.iter().enumerate() {
        texture_names.insert(idx as u32, tex_desc.name.clone());
        let base_data = tex_desc.mips.first().map_or(&[][..], |m| m.data.as_slice());

        let (mip_data, mip_count) = if !base_data.is_empty()
            && tex_desc.width > 0
            && tex_desc.height > 0
        {
            goldsrc_formats::ir::generate_rgba8_mipmaps(tex_desc.width, tex_desc.height, base_data)
        } else {
            (base_data.to_vec(), 1)
        };

        let img = Image {
            data: mip_data,
            texture_descriptor: bevy::render::render_resource::TextureDescriptor {
                label: None,
                size: bevy::render::render_resource::Extent3d {
                    width: tex_desc.width.max(1),
                    height: tex_desc.height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: mip_count,
                sample_count: 1,
                dimension: bevy::render::render_resource::TextureDimension::D2,
                format: bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                usage: bevy::render::render_resource::TextureUsages::TEXTURE_BINDING
                    | bevy::render::render_resource::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            sampler: ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                address_mode_w: ImageAddressMode::Repeat,
                mag_filter: bevy::image::ImageFilterMode::Linear,
                min_filter: bevy::image::ImageFilterMode::Linear,
                mipmap_filter: bevy::image::ImageFilterMode::Linear,
                anisotropy_clamp: 16,
                ..default()
            }),
            texture_view_descriptor: None,
            asset_usage: bevy::render::render_asset::RenderAssetUsages::default(),
        };

        let img_handle = images.add(img);
        let is_cutout = tex_desc.name.starts_with('{')
            || tex_desc
                .mips
                .first()
                .is_some_and(|m| m.data.as_chunks::<4>().0.iter().any(|p| p[3] == 0));

        texture_images.insert(idx as u32, img_handle);
        texture_cutout.insert(idx as u32, is_cutout);
    }

    let fallback_image_handle = images.add(Image::default());
    let mut material_cache: HashMap<
        (u32, u32, u8, [u8; 3]),
        Handle<bsp_material::GoldSrcBspMaterial>,
    > = HashMap::new();

    let partitioned = to_bevy_submeshes(&res.mesh_buffer);
    for part in partitioned {
        let mesh_handle = meshes.add(part.mesh);
        let tex_name_check = texture_names
            .get(&part.material_id)
            .map_or("", String::as_str)
            .to_ascii_lowercase();
        if tex_name_check == "sky" {
            let mut entity_cmds = commands.spawn((
                Mesh3d(mesh_handle),
                MeshMaterial3d(sky_mat_handle.clone()),
                Transform::from_xyz(0.0, 0.0, 0.0),
            ));
            if let Some(ref submodel) = part.submodel_id {
                entity_cmds.insert(crate::entity::BspSubmodelMesh {
                    model: submodel.clone(),
                });
            }
            continue;
        }
        let key = (
            part.material_id,
            part.render_mode,
            part.render_amt,
            part.render_color,
        );

        let mat_handle = material_cache.entry(key).or_insert_with(|| {
            let img_handle = texture_images
                .get(&part.material_id)
                .cloned()
                .unwrap_or_else(|| fallback_image_handle.clone());
            let is_cutout = texture_cutout
                .get(&part.material_id)
                .copied()
                .unwrap_or(false);

            let tex_name = texture_names
                .get(&part.material_id)
                .map_or("", String::as_str)
                .to_ascii_lowercase();

            let is_glass = tex_name.contains("glass") || tex_name.contains("window");
            let is_water = tex_name.starts_with('!')
                || tex_name.contains("water")
                || tex_name.contains("river");

            let alpha_mode =
                if (part.render_mode == 2 && is_glass) || part.render_mode == 3 || is_water {
                    AlphaMode::Blend
                } else if is_cutout || part.render_mode == 4 {
                    AlphaMode::Mask(0.5)
                } else {
                    AlphaMode::Opaque
                };

            let render_mode = if is_water {
                5
            } else if is_cutout {
                4
            } else {
                part.render_mode
            };

            let handle = bsp_materials.add(bsp_material::GoldSrcBspMaterial {
                diffuse_texture: img_handle,
                lightmap_texture: lm_handle.clone(),
                uniform: bsp_material::GoldSrcBspMaterialUniform {
                    overbright: 2.0,
                    alpha_cutoff: 0.5,
                    render_mode,
                    render_amt: f32::from(part.render_amt),
                    flashlight_active: 0,
                    flashlight_radius: 92.0,
                    flashlight_intensity: 0.0,
                    flashlight_pos: Vec3::ZERO,
                    flashlight_dir: Vec3::Z,
                    water_alpha: 0.65,
                    time: 0.0,
                },
                cull_mode: if is_glass || is_water {
                    None
                } else {
                    Some(bevy::render::render_resource::Face::Back)
                },
                alpha_mode,
            });
            dyn_mats.all.push(handle.clone());
            if render_mode == 5 {
                dyn_mats.water.push(handle.clone());
            }
            handle
        });

        let mut entity_cmds = commands.spawn((
            WorldLevelEntity,
            Mesh3d(mesh_handle),
            MeshMaterial3d(mat_handle.clone()),
            Transform::from_xyz(0.0, 0.0, 0.0),
        ));

        if let Some(ref submodel) = part.submodel_id {
            entity_cmds.insert(crate::entity::BspSubmodelMesh {
                model: submodel.clone(),
            });
        }
    }

    if let Some(cs) = conn_state {
        *cs = crate::vgui2::ConnectionState::Connected;
    }

    if let Some((gs_origin, gs_angle)) = res.spawn_point
        && let Ok((mut tf, mut player)) = player_q.get_single_mut()
    {
        let origin = [gs_origin[0], gs_origin[1], gs_origin[2] + 18.0];
        player.sim.current.origin = origin;
        player.sim.previous.origin = origin;
        player.sim.current.velocity = [0.0; 3];
        player.sim.previous.velocity = [0.0; 3];
        player.yaw = (gs_angle - 90.0).to_radians();
        player.pitch = 0.0;
        player.is_active = true;
        tf.translation = Vec3::new(
            origin[0],
            origin[2] + goldsrc_engine_physics::VEC_VIEW_STANDING,
            -origin[1],
        );
        tf.rotation = Quat::from_rotation_y(player.yaw);
    }

    tracing::info!(
        map = %res.map_name,
        vertex_count = res.mesh_buffer.vertex_count(),
        index_count = res.mesh_buffer.index_count(),
        texture_count = res.textures.len(),
        blake3_prefix = %blake3::Hash::from_bytes(res.flat_cache_hash).to_hex()[..12],
        "Committed Async BSP30 Level & FlatCache to GPU"
    );

    commands.run_system_cached(crate::entity::spawn_bsp_interactive_entities);
    commands.run_system_cached(crate::studio::spawn_map_studio_entities);
}

/// Polls `PendingAsyncLevelLoad` on `AsyncComputeTaskPool` and commits GPU meshes on completion.
#[allow(clippy::too_many_arguments)]
pub fn poll_async_level_load_system(
    mut commands: Commands,
    pending_opt: Option<ResMut<PendingAsyncLevelLoad>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut bsp_materials: ResMut<Assets<bsp_material::GoldSrcBspMaterial>>,
    mut sky_materials: ResMut<Assets<bsp_material::GoldSrcSkyMaterial>>,
    mut dyn_mats: ResMut<BspDynamicMaterials>,
    mut images: ResMut<Assets<Image>>,
    mut pvs_res: ResMut<BspPvsResource>,
    mut cached_col: ResMut<crate::player::CachedWorldCollision>,
    mut current_map: ResMut<CurrentMapInfo>,
    mut conn_state: Option<ResMut<crate::vgui2::ConnectionState>>,
    mut player_q: Query<(&mut Transform, &mut crate::player::PlayerController)>,
) {
    let Some(mut pending) = pending_opt else {
        return;
    };
    let Some(result_opt) = bevy::tasks::futures_lite::future::block_on(
        bevy::tasks::futures_lite::future::poll_once(&mut pending.task),
    ) else {
        return;
    };
    let is_startup = pending.is_startup;
    let map_name = pending.map_name.clone();
    commands.remove_resource::<PendingAsyncLevelLoad>();

    if let Some(res) = result_opt {
        commit_async_level_result(
            &mut commands,
            res,
            &mut meshes,
            &mut materials,
            &mut bsp_materials,
            &mut sky_materials,
            &mut dyn_mats,
            &mut images,
            &mut pvs_res,
            &mut cached_col,
            &mut current_map,
            conn_state.as_deref_mut(),
            &mut player_q,
        );
    } else if is_startup {
        tracing::warn!(map = %map_name, "Async BSP load failed, spawning fallback grid arena");
        let plane_mesh = meshes.add(Plane3d::default().mesh().size(1000.0, 1000.0));
        let plane_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.25, 0.35, 0.45),
            perceptual_roughness: 0.7,
            ..default()
        });
        commands.spawn((
            Mesh3d(plane_mesh),
            MeshMaterial3d(plane_mat),
            Transform::IDENTITY,
        ));
    }
}

#[allow(clippy::too_many_lines)]
pub fn setup_level(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut dyn_mats: ResMut<BspDynamicMaterials>,
) {
    dyn_mats.all.clear();
    dyn_mats.water.clear();
    commands.init_resource::<crate::sprite::DecalSoABatch>();
    commands.insert_resource(AmbientLight {
        color: Color::srgb(0.92, 0.92, 0.96),
        brightness: 180.0,
    });

    let cli_map = std::env::args().nth(1);
    let bsp_path_opt = resolve_bsp_path(cli_map.as_deref());
    let bsp_path = bsp_path_opt.as_deref().unwrap_or_else(|| Path::new(""));

    let map_stem = bsp_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_aztec = map_stem.contains("aztec");
    commands.insert_resource(CurrentMapInfo {
        map_name: map_stem.clone(),
        is_aztec,
    });

    if bsp_path.exists() {
        let pending = spawn_async_level_load_task(bsp_path.to_path_buf(), map_stem, true);
        commands.insert_resource(pending);
    } else {
        tracing::warn!("Sample BSP map not found, spawning fallback grid arena");
        let plane_mesh = meshes.add(Plane3d::default().mesh().size(1000.0, 1000.0));
        let plane_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.25, 0.35, 0.45),
            perceptual_roughness: 0.7,
            ..default()
        });
        commands.spawn((
            Mesh3d(plane_mesh),
            MeshMaterial3d(plane_mat),
            Transform::IDENTITY,
        ));
    }

    // 3. Spawn Tournament First-Person Player Camera (with Spectator mode support via 'M' / 'F3')
    let (spawn_pos, spawn_yaw) = ([0.0, 0.0, 36.0], 0.0);
    let bevy_spawn_pos = Vec3::new(
        spawn_pos[0],
        spawn_pos[2] + goldsrc_engine_physics::VEC_VIEW_STANDING,
        -spawn_pos[1],
    );
    let bevy_yaw = (0.0_f32 - 90.0_f32).to_radians();

    let mut initial_grading = bevy::render::view::ColorGrading::default();
    crate::video_settings::VideoSettings::default().apply_to_color_grading(&mut initial_grading);

    commands
        .spawn((
            Camera3d::default(),
            Camera {
                clear_color: bevy::render::camera::ClearColorConfig::Custom(Color::srgb(
                    0.12, 0.15, 0.2,
                )),
                ..default()
            },
            Projection::Perspective(PerspectiveProjection {
                fov: 74.0f32.to_radians(),
                near: 1.0,
                far: 20000.0,
                ..default()
            }),
            bevy::audio::SpatialListener::new(2.0),
            bevy::core_pipeline::tonemapping::Tonemapping::None,
            initial_grading,
            bevy::render::view::RenderLayers::from_layers(&[0, 2]),
            Transform::from_translation(bevy_spawn_pos)
                .with_rotation(Quat::from_rotation_y(bevy_yaw)),
            crate::combat::PlayerWeaponInventory::default(),
            crate::combat::ActiveWeaponState::default(),
            crate::combat::PlayerRecoil::default(),
            crate::player::PlayerFlashlight::default(),
            crate::player::PlayerController {
                sim: goldsrc_engine_physics::FixedSubtickSimulator::new(spawn_pos, spawn_yaw),
                pitch: 0.0,
                yaw: bevy_yaw,
                mouse_sensitivity: 0.002,
                is_active: true,
                ..default()
            },
            SpectatorCamera {
                move_speed: 600.0,
                sprint_multiplier: 2.5,
                look_sensitivity: 0.002,
                pitch: 0.0,
                yaw: bevy_yaw,
                is_active: false,
                ..default()
            },
        ))
        .with_children(|parent| {
            // Viewmodel Key Light locked to Camera Space (upper-right)
            parent.spawn((
                ViewModelSunLight,
                DirectionalLight {
                    color: Color::srgb(1.0, 0.98, 0.92),
                    illuminance: 2800.0,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, -0.4, -0.6, 0.0)),
                bevy::render::view::RenderLayers::from_layers(&[
                    crate::studio::viewmodel::VIEWMODEL_RENDER_LAYER,
                    2,
                ]),
            ));
            // Viewmodel Fill Light locked to Camera Space (lower-left, GoldSrc Half-Lambert parity)
            parent.spawn((
                ViewModelFillLight,
                DirectionalLight {
                    color: Color::srgb(0.92, 0.95, 0.98),
                    illuminance: 2000.0,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, 0.5, 0.8, 0.0)),
                bevy::render::view::RenderLayers::from_layers(&[
                    crate::studio::viewmodel::VIEWMODEL_RENDER_LAYER,
                    2,
                ]),
            ));
        });
}

/// Parses entity string lumps and spawns authentic PointLight fixtures and environment lighting.
#[allow(clippy::too_many_lines, dead_code)]
fn spawn_bsp_lights(commands: &mut Commands, entities_bytes: &[u8]) {
    let Ok(entities_str) = std::str::from_utf8(entities_bytes) else {
        return;
    };

    let mut light_count = 0;
    for block in entities_str.split('}') {
        let mut classname = "";
        let mut origin_str = "";
        let mut light_str = "";
        let mut rendercolor_str = "";
        let mut renderamt = 100u32;

        for line in block.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("\"classname\"")
                && let Some(c) = trimmed.split('"').nth(3)
            {
                classname = c;
            } else if trimmed.starts_with("\"origin\"")
                && let Some(o) = trimmed.split('"').nth(3)
            {
                origin_str = o;
            } else if trimmed.starts_with("\"_light\"")
                && let Some(l) = trimmed.split('"').nth(3)
            {
                light_str = l;
            } else if trimmed.starts_with("\"rendercolor\"")
                && let Some(rc) = trimmed.split('"').nth(3)
            {
                rendercolor_str = rc;
            } else if trimmed.starts_with("\"renderamt\"")
                && let Some(ra) = trimmed.split('"').nth(3)
            {
                renderamt = ra.parse::<u32>().unwrap_or(100);
            }
        }

        if origin_str.is_empty() {
            continue;
        }

        let mut parts = origin_str.split_whitespace();
        let (Some(xs), Some(ys), Some(zs)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(fx), Ok(fy), Ok(fz)) = (xs.parse::<f32>(), ys.parse::<f32>(), zs.parse::<f32>())
        else {
            continue;
        };

        // GoldSrc (Z-up) -> Bevy (Y-up): X = X, Y = Z, Z = -Y
        let bevy_pos = Vec3::new(fx, fz, -fy);

        if classname == "light" || classname == "light_spot" || classname == "env_glow" {
            let mut r = 255.0f32;
            let mut g = 255.0f32;
            let mut b = 255.0f32;
            let mut intensity = 200.0f32;

            let color_src = if light_str.is_empty() {
                rendercolor_str
            } else {
                light_str
            };

            if !color_src.is_empty() {
                let mut cparts = color_src.split_whitespace();
                if let (Some(rs), Some(gs), Some(bs)) =
                    (cparts.next(), cparts.next(), cparts.next())
                {
                    r = rs.parse::<f32>().unwrap_or(255.0);
                    g = gs.parse::<f32>().unwrap_or(255.0);
                    b = bs.parse::<f32>().unwrap_or(255.0);
                }
                if let Some(ints) = cparts.next() {
                    intensity = ints.parse::<f32>().unwrap_or(200.0);
                } else if classname == "env_glow" {
                    intensity = (renderamt as f32) * 1.5;
                }
            }

            let color = Color::srgb(
                (r / 255.0).clamp(0.0, 1.0),
                (g / 255.0).clamp(0.0, 1.0),
                (b / 255.0).clamp(0.0, 1.0),
            );

            // Scale to Bevy lumens for unscaled GoldSrc world dimensions:
            // At GoldSrc room distance (d ~ 150-300 units), 250,000 lumens/intensity delivers ~300 lux locally
            let lumens = (intensity * 250_000.0).clamp(5_000_000.0, 60_000_000.0);
            let radius_range = (intensity * 4.0).clamp(300.0, 1000.0);

            commands.spawn((
                PointLight {
                    color,
                    intensity: lumens,
                    range: radius_range,
                    radius: 12.0,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_translation(bevy_pos),
            ));
            light_count += 1;
        }
    }
    tracing::info!(
        spawned_lights = light_count,
        "Spawned GoldSrc BSP PointLights and Environment Illuminators"
    );
}

/// Dynamically adjusts Viewmodel illumination matching GoldSrc `R_LightPoint`.
///
/// Traces upward from the player origin to probe sky visibility and ceiling proximity, smoothly
/// modulating sun intensity and ambient fill between sunny courtyards and dark indoor tunnels.
#[allow(clippy::type_complexity)]
pub fn update_viewmodel_dynamic_lighting_system(
    time: Res<Time>,
    player_query: Query<&crate::player::PlayerController>,
    collision_res: Option<Res<crate::player::CachedWorldCollision>>,
    mut sun_query: Query<
        &mut DirectionalLight,
        (With<ViewModelSunLight>, Without<ViewModelFillLight>),
    >,
    mut fill_query: Query<
        &mut DirectionalLight,
        (With<ViewModelFillLight>, Without<ViewModelSunLight>),
    >,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let Ok(player) = player_query.get_single() else {
        return;
    };
    let ori = player.sim.current.origin;
    let eye_z = ori[2] + player.sim.current.view_height;

    // Default outdoor lighting values
    let mut is_outdoor = true;
    let mut ceiling_dist = 2048.0;

    if let Some(col_res) = &collision_res
        && col_res.is_loaded()
    {
        use goldsrc_engine_physics::WorldTrace;
        let start = [ori[0], ori[1], eye_z];
        let end = [ori[0], ori[1], eye_z + 2048.0];
        let tr = col_res.trace_player_hull(start, end, 0);
        if !col_res.is_sky_hit(start, &tr) && tr.fraction < 0.99 {
            is_outdoor = false;
            ceiling_dist = (tr.endpos[2] - eye_z).max(32.0);
        }
    }

    let (target_sun, target_fill) = if is_outdoor {
        (2800.0, 2000.0)
    } else {
        // In indoor corridors / ducts (like de_nuke vents with low ceilings ~64 units),
        // scale lighting down authentically without dropping into silhouette darkness (GoldSrc ambient floor ~0.18).
        let factor = (ceiling_dist / 384.0).clamp(0.18, 0.90);
        (2200.0 * factor, 1600.0 * factor)
    };

    let blend_speed = (dt * 8.0).min(1.0);

    for mut sun in &mut sun_query {
        sun.illuminance += (target_sun - sun.illuminance) * blend_speed;
    }
    for mut fill in &mut fill_query {
        fill.illuminance += (target_fill - fill.illuminance) * blend_speed;
    }
}

fn build_bsp_decal_faces(
    bsp: &goldsrc_formats::codecs::legacy::bsp::BspLevel<'_>,
    textures: &[goldsrc_formats::ir::TextureDescriptor],
) -> Vec<crate::sprite::BspDecalFace> {
    let mut out = Vec::with_capacity(bsp.faces.len());
    for (model_index, model) in bsp.models.iter().enumerate() {
        let first_face = model.first_face as usize;
        let num_faces = model.num_faces as usize;
        if first_face + num_faces > bsp.faces.len() {
            continue;
        }
        for face in &bsp.faces[first_face..first_face + num_faces] {
            let tex_info_idx = face.texture_info_id as usize;
            let skip = bsp.texture_infos.get(tex_info_idx).is_some_and(|ti| {
                textures.get(ti.texture_id as usize).is_some_and(|t| {
                    let n = t.name.to_ascii_lowercase();
                    n == "sky"
                        || n == "aaatrigger"
                        || n == "clip"
                        || n == "origin"
                        || n == "{invisible"
                        || n.starts_with('*')
                        || n.starts_with('!')
                })
            });
            if skip {
                continue;
            }
            let Some(plane) = bsp.planes.get(face.plane_id as usize) else {
                continue;
            };
            let sign = if face.side == 0 { 1.0 } else { -1.0 };
            let normal = Vec3::new(
                plane.normal[0] * sign,
                plane.normal[2] * sign,
                -plane.normal[1] * sign,
            )
            .normalize_or_zero();
            if normal.length_squared() < 0.5 {
                continue;
            }

            let first_edge = face.first_surfedge_id as usize;
            let num_edges = face.surfedges_num as usize;
            if first_edge + num_edges > bsp.surfedges.len() {
                continue;
            }

            let mut vertices = Vec::with_capacity(num_edges);
            let mut aabb_min = Vec3::splat(f32::INFINITY);
            let mut aabb_max = Vec3::splat(f32::NEG_INFINITY);

            for &surfedge in &bsp.surfedges[first_edge..first_edge + num_edges] {
                let (edge_idx, reverse) = if surfedge >= 0 {
                    (surfedge as usize, false)
                } else {
                    (surfedge.unsigned_abs() as usize, true)
                };
                if let Some(edge) = bsp.edges.get(edge_idx) {
                    let v_idx = if reverse {
                        edge.vertices[1] as usize
                    } else {
                        edge.vertices[0] as usize
                    };
                    if let Some(v) = bsp.vertices.get(v_idx) {
                        let bv = Vec3::new(v[0], v[2], -v[1]);
                        aabb_min = aabb_min.min(bv);
                        aabb_max = aabb_max.max(bv);
                        vertices.push(bv);
                    }
                }
            }

            if vertices.len() >= 3 {
                let plane_dist = vertices[0].dot(normal);
                out.push(crate::sprite::BspDecalFace {
                    model_index,
                    aabb_min,
                    aabb_max,
                    normal,
                    plane_dist,
                    vertices,
                });
            }
        }
    }
    out
}

#[derive(Default)]
pub struct BspShaderSyncCache {
    initialized: bool,
    active: u32,
    pos: Vec3,
    dir: Vec3,
    intensity: f32,
    water_alpha: f32,
}

/// Updates dynamic shader parameters across active BSP world materials:
/// - Real-time GoldSrc flashlight dynamic lighting (`CL_UpdateFlashlight` trace + `R_AddDynamicLights`).
/// - Real-time animated water sine ripples (`r_wateralpha` parity).
#[allow(clippy::too_many_arguments)]
pub fn update_bsp_materials_dynamic_system(
    time: Res<Time>,
    collision_res: Option<Res<crate::player::CachedWorldCollision>>,
    player_query: Query<
        (&GlobalTransform, &crate::player::PlayerFlashlight),
        With<crate::player::PlayerController>,
    >,
    video_settings: Option<Res<crate::video_settings::VideoSettings>>,
    dyn_mats: Res<BspDynamicMaterials>,
    mut cache: Local<BspShaderSyncCache>,
    mut bsp_materials: ResMut<Assets<bsp_material::GoldSrcBspMaterial>>,
) {
    const FLASHLIGHT_MAX_DIST: f32 = 2048.0;
    const FLASHLIGHT_DLIGHT_RADIUS: f32 = 92.0;

    let t = time.elapsed_secs();
    let (active, pos, dir, intensity) = if let Ok((gt, flash)) = player_query.get_single()
        && flash.is_on
    {
        let eye_pos = gt.translation();
        let forward = gt.forward().as_vec3();
        if let Some(col_res) = collision_res.as_ref()
            && col_res.is_loaded()
        {
            use goldsrc_engine_physics::WorldTrace;
            let end = eye_pos + forward * FLASHLIGHT_MAX_DIST;
            let gs_start = [eye_pos.x, -eye_pos.z, eye_pos.y];
            let tr = col_res.trace_player_hull(gs_start, [end.x, -end.z, end.y], 0);
            if tr.fraction < 1.0 && !col_res.is_sky_hit(gs_start, &tr) {
                let hit_pos = Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1]);
                let norm = Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                let hit_dist = tr.fraction * FLASHLIGHT_MAX_DIST;
                let falloff = if hit_dist < 500.0 {
                    1.0
                } else {
                    let ratio = 500.0 / hit_dist;
                    ratio * ratio
                };
                (1u32, hit_pos + norm * 3.0, forward, 0.72 * falloff)
            } else {
                (0u32, Vec3::ZERO, Vec3::Z, 0.0)
            }
        } else {
            (0u32, Vec3::ZERO, Vec3::Z, 0.0)
        }
    } else {
        (0u32, Vec3::ZERO, Vec3::Z, 0.0)
    };

    let water_alpha = video_settings.map_or(0.65, |vs| vs.water_alpha);
    let global_changed = !cache.initialized
        || cache.active != active
        || (cache.water_alpha - water_alpha).abs() > 1e-4
        || (active == 1
            && (cache.pos.distance_squared(pos) > 0.01
                || cache.dir.distance_squared(dir) > 1e-5
                || (cache.intensity - intensity).abs() > 1e-3));

    if global_changed {
        cache.initialized = true;
        cache.active = active;
        cache.pos = pos;
        cache.dir = dir;
        cache.intensity = intensity;
        cache.water_alpha = water_alpha;

        for handle in &dyn_mats.all {
            if let Some(mat) = bsp_materials.get_mut(handle) {
                mat.uniform.time = t;
                mat.uniform.flashlight_active = active;
                mat.uniform.water_alpha = water_alpha;
                if active == 1 {
                    mat.uniform.flashlight_pos = pos;
                    mat.uniform.flashlight_dir = dir;
                    mat.uniform.flashlight_radius = FLASHLIGHT_DLIGHT_RADIUS;
                    mat.uniform.flashlight_intensity = intensity;
                }
            }
        }
    } else {
        // Only water materials need per-frame ripple `time` updates when flashlight & settings are idle.
        for handle in &dyn_mats.water {
            if let Some(mat) = bsp_materials.get_mut(handle) {
                mat.uniform.time = t;
            }
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct WorldEntityCleanupQueries<'w, 's> {
    level_ents: Query<'w, 's, Entity, With<WorldLevelEntity>>,
    studio_ents: Query<'w, 's, Entity, With<crate::studio::WorldStudioEntity>>,
    breakables: Query<'w, 's, Entity, With<crate::entity::BreakableEntity>>,
    doors: Query<'w, 's, Entity, With<crate::entity::DoorEntity>>,
    c4: Query<'w, 's, Entity, With<crate::combat::weapon::PlantedC4>>,
    dropped: Query<'w, 's, Entity, With<crate::combat::weapon::DroppedWeapon>>,
    decals: Query<'w, 's, Entity, With<crate::sprite::BulletHoleDecal>>,
    ambient: Query<'w, 's, Entity, With<crate::entity::AmbientAudioEntity>>,
    gibs: Query<'w, 's, Entity, With<crate::entity::GibParticle>>,
    hostages: Query<'w, 's, Entity, With<crate::studio::HostageEntity>>,
}

fn despawn_all_world_entities(commands: &mut Commands, q: &WorldEntityCleanupQueries) {
    for e in q
        .level_ents
        .iter()
        .chain(q.studio_ents.iter())
        .chain(q.breakables.iter())
        .chain(q.doors.iter())
        .chain(q.c4.iter())
        .chain(q.dropped.iter())
        .chain(q.decals.iter())
        .chain(q.ambient.iter())
        .chain(q.gibs.iter())
        .chain(q.hostages.iter())
    {
        commands.entity(e).despawn_recursive();
    }
}

fn handle_disconnect_cleanup_system(
    mut commands: Commands,
    mut events: EventReader<crate::vgui2::UiDisconnectEvent>,
    q: WorldEntityCleanupQueries,
    mut decal_batch: Option<ResMut<crate::sprite::DecalSoABatch>>,
) {
    for _ in events.read() {
        despawn_all_world_entities(&mut commands, &q);
        if let Some(ref mut batch) = decal_batch {
            batch.clear();
        }
    }
}

fn clear_disconnected_map_state(
    cached_col: &mut crate::player::CachedWorldCollision,
    current_map: &mut CurrentMapInfo,
    conn_state: &mut crate::vgui2::ConnectionState,
    player_q: &mut Query<(&mut Transform, &mut crate::player::PlayerController)>,
) {
    *conn_state = crate::vgui2::ConnectionState::Disconnected;
    cached_col.clear();
    current_map.map_name.clear();
    current_map.is_aztec = false;
    if let Ok((_, mut player)) = player_q.get_single_mut() {
        player.is_active = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_load_map_request_system(
    mut commands: Commands,
    mut events: EventReader<crate::vgui2::LoadMapRequestEvent>,
    q: WorldEntityCleanupQueries,
    mut cached_col: ResMut<crate::player::CachedWorldCollision>,
    mut current_map: ResMut<CurrentMapInfo>,
    mut conn_state: ResMut<crate::vgui2::ConnectionState>,
    mut player_q: Query<(&mut Transform, &mut crate::player::PlayerController)>,
    mut decal_batch: Option<ResMut<crate::sprite::DecalSoABatch>>,
) {
    for ev in events.read() {
        let Some(bsp_path) = resolve_bsp_path(Some(&ev.map_name)) else {
            tracing::warn!(map = %ev.map_name, "LoadMapRequestEvent: BSP file not found");
            clear_disconnected_map_state(
                &mut cached_col,
                &mut current_map,
                &mut conn_state,
                &mut player_q,
            );
            continue;
        };

        despawn_all_world_entities(&mut commands, &q);
        if let Some(ref mut batch) = decal_batch {
            batch.clear();
        }

        let map_stem = bsp_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&ev.map_name)
            .to_ascii_lowercase();
        let pending = spawn_async_level_load_task(bsp_path, map_stem.clone(), false);
        commands.insert_resource(pending);
        tracing::info!(map = %map_stem, "Dispatched async BSP map transpile on AsyncComputeTaskPool");
    }
}
