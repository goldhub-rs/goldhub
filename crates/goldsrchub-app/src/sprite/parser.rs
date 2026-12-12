use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::mesh::MeshVertexBufferLayoutRef;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use goldsrc_formats::codecs::AssetDecoder;
use goldsrc_formats::codecs::legacy::{SpriteData, SpriteDecoder, Wad3Decoder};

use crate::audio::GameSearchPaths;

/// Cached GPU-ready sprite data.
#[derive(Clone)]
pub struct SpriteAsset {
    pub materials: Vec<Handle<StandardMaterial>>,
    pub width: u32,
    pub height: u32,
    pub tex_format: u32,
}

/// Pipeline extension disabling depth testing (`GL_DEPTH_TEST` off) for GoldSrc `kRenderGlow` halos.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct GlowNoDepthExtension {}

impl MaterialExtension for GlowNoDepthExtension {
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(ref mut ds) = descriptor.depth_stencil {
            ds.depth_compare = CompareFunction::Always;
            ds.depth_write_enabled = false;
        }
        Ok(())
    }
}

/// Additive unlit material rendered without depth clipping for GoldSrc `env_glow` entities.
pub type GlowMaterial = ExtendedMaterial<StandardMaterial, GlowNoDepthExtension>;

/// Resource managing decoded sprites and materials.
#[derive(Resource)]
pub struct SpriteStore {
    pub sprites: HashMap<String, SpriteAsset>,
    pub decals: HashMap<String, Handle<StandardMaterial>>,
    pub decals_wad_cache: Option<Vec<u8>>,
    pub unit_quad_mesh: Option<Handle<Mesh>>,
    pub spark_streak_mesh: Option<Handle<Mesh>>,
    pub spark_mat_bright: Option<Handle<StandardMaterial>>,
    pub spark_mat_amber: Option<Handle<StandardMaterial>>,
    pub smoke_cloud_mesh: Option<Handle<Mesh>>,
    pub spark_dot_mat: Option<Handle<StandardMaterial>>,
    pub brass_mesh: Option<Handle<Mesh>>,
    pub brass_mat: Option<Handle<StandardMaterial>>,
    pub unit_sphere_mesh: Option<Handle<Mesh>>,
    pub blood_mat: Option<Handle<StandardMaterial>>,
    pub dust_puff_mat: Option<Handle<StandardMaterial>>,
    pub bullet_tracer_mat: Option<Handle<StandardMaterial>>,
    pub grenade_fallback_mat: Option<Handle<StandardMaterial>>,
    pub flashlight_mat: Option<Handle<StandardMaterial>>,
    /// Cvar `r_decal_corner_wrap` toggle (`true` enables L-corner perpendicular face projection).
    pub corner_wrap_enabled: bool,
    /// Maximum distance (world units) from a perpendicular L-corner plane for wrap projection.
    pub corner_wrap_dist: f32,
}

impl Default for SpriteStore {
    fn default() -> Self {
        Self {
            sprites: HashMap::new(),
            decals: HashMap::new(),
            decals_wad_cache: None,
            unit_quad_mesh: None,
            spark_streak_mesh: None,
            spark_mat_bright: None,
            spark_mat_amber: None,
            smoke_cloud_mesh: None,
            spark_dot_mat: None,
            brass_mesh: None,
            brass_mat: None,
            unit_sphere_mesh: None,
            blood_mat: None,
            dust_puff_mat: None,
            bullet_tracer_mat: None,
            grenade_fallback_mat: None,
            flashlight_mat: None,
            corner_wrap_enabled: true,
            corner_wrap_dist: 3.5,
        }
    }
}

impl SpriteStore {
    pub fn get_or_create_unit_quad(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        if let Some(ref handle) = self.unit_quad_mesh {
            handle.clone()
        } else {
            let handle = meshes.add(Rectangle::new(1.0, 1.0).mesh());
            self.unit_quad_mesh = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_spark_streak_mesh(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        if let Some(ref handle) = self.spark_streak_mesh {
            handle.clone()
        } else {
            let handle = meshes.add(Rectangle::new(1.4, 5.5).mesh());
            self.spark_streak_mesh = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_smoke_cloud_mesh(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        if let Some(ref handle) = self.smoke_cloud_mesh {
            handle.clone()
        } else {
            let handle = meshes.add(Rectangle::new(210.0, 210.0).mesh());
            self.smoke_cloud_mesh = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_brass_mesh_and_mat(
        &mut self,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> (Handle<Mesh>, Handle<StandardMaterial>) {
        let mesh = self
            .brass_mesh
            .get_or_insert_with(|| meshes.add(Cylinder::new(0.6, 2.8).mesh()))
            .clone();
        let mat = self
            .brass_mat
            .get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgb(0.92, 0.76, 0.22),
                    metallic: 0.90,
                    perceptual_roughness: 0.25,
                    ..default()
                })
            })
            .clone();
        (mesh, mat)
    }

    pub fn get_or_create_spark_dot_mat(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        dot_tex: Option<Handle<Image>>,
        base_color: Color,
        emissive: LinearRgba,
    ) -> Handle<StandardMaterial> {
        self.spark_dot_mat
            .get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color,
                    base_color_texture: dot_tex,
                    emissive,
                    alpha_mode: AlphaMode::Add,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                })
            })
            .clone()
    }

    pub fn get_or_create_unit_sphere(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        if let Some(ref handle) = self.unit_sphere_mesh {
            handle.clone()
        } else {
            let handle = meshes.add(Sphere::new(1.0).mesh().ico(1).unwrap());
            self.unit_sphere_mesh = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_blood_mat(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        if let Some(ref handle) = self.blood_mat {
            handle.clone()
        } else {
            let mat = StandardMaterial {
                base_color: Color::srgb(0.55, 0.02, 0.02),
                unlit: true,
                ..default()
            };
            let handle = materials.add(mat);
            self.blood_mat = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_dust_puff_mat(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        if let Some(ref handle) = self.dust_puff_mat {
            handle.clone()
        } else {
            let mat = StandardMaterial {
                base_color: Color::srgba(0.85, 0.82, 0.78, 0.35),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            };
            let handle = materials.add(mat);
            self.dust_puff_mat = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_bullet_tracer_mat(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        if let Some(ref handle) = self.bullet_tracer_mat {
            handle.clone()
        } else {
            let mat = StandardMaterial {
                base_color: Color::srgba(1.0, 0.9, 0.4, 0.8),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                ..default()
            };
            let handle = materials.add(mat);
            self.bullet_tracer_mat = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_grenade_mat(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        if let Some(ref handle) = self.grenade_fallback_mat {
            handle.clone()
        } else {
            let mat = StandardMaterial {
                base_color: Color::srgb(0.2, 0.35, 0.15),
                perceptual_roughness: 0.8,
                ..default()
            };
            let handle = materials.add(mat);
            self.grenade_fallback_mat = Some(handle.clone());
            handle
        }
    }

    pub fn get_or_create_flashlight_mat(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        const DIM: usize = 64;
        if let Some(ref handle) = self.flashlight_mat {
            return handle.clone();
        }
        let mut data = Vec::with_capacity(DIM * DIM * 4);
        let center = (DIM as f32 - 1.0) * 0.5;
        let radius = center;
        for y in 0..DIM {
            for x in 0..DIM {
                let dx = (x as f32 - center) / radius;
                let dy = (y as f32 - center) / radius;
                let dist = dx.hypot(dy);
                if dist >= 1.0 {
                    data.extend_from_slice(&[0, 0, 0, 0]);
                } else {
                    let t = (1.0 - dist).clamp(0.0, 1.0);
                    let smooth = t * t * (3.0 - 2.0 * t);
                    let a = (smooth * 240.0) as u8;
                    data.extend_from_slice(&[255, 250, 235, a]);
                }
            }
        }
        let image = Image::new(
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
        let img_handle = images.add(image);
        let mat = StandardMaterial {
            base_color_texture: Some(img_handle),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            depth_bias: 200.0,
            ..default()
        };
        let mat_handle = materials.add(mat);
        self.flashlight_mat = Some(mat_handle.clone());
        mat_handle
    }

    /// Loads or retrieves a cached GoldSrc sprite by relative path (e.g. "sprites/muzzleflash1.spr").
    pub fn get_or_load_sprite(
        &mut self,
        sprite_path: &str,
        search_paths: &GameSearchPaths,
        images: &mut ResMut<Assets<Image>>,
        materials: &mut ResMut<Assets<StandardMaterial>>,
    ) -> Option<SpriteAsset> {
        let key = sprite_path.replace('\\', "/").to_lowercase();
        if let Some(cached) = self.sprites.get(&key) {
            return Some(cached.clone());
        }

        let file_path = resolve_file_path(sprite_path, search_paths)?;
        let raw_bytes = fs::read(&file_path).ok()?;
        let decoder = SpriteDecoder;
        let sprite: SpriteData = decoder.decode(&raw_bytes).ok()?;

        let is_blood = key.contains("blood");
        let mut mat_handles = Vec::with_capacity(sprite.frames.len());
        for frame in &sprite.frames {
            let mut rgba_pixels = frame.rgba_pixels.clone();
            if is_blood {
                for pixel in rgba_pixels.as_chunks_mut::<4>().0 {
                    if pixel[3] > 0 {
                        // Tint grayscale blood sprite to iconic CS 1.6 deep arterial red
                        let lum =
                            (u16::from(pixel[0]) + u16::from(pixel[1]) + u16::from(pixel[2])) / 3;
                        pixel[0] = ((lum * 200) / 255) as u8;
                        pixel[1] = ((lum * 20) / 255) as u8;
                        pixel[2] = ((lum * 20) / 255) as u8;
                    }
                }
            }

            let image = Image::new(
                Extent3d {
                    width: frame.width,
                    height: frame.height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                rgba_pixels,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            let img_handle = images.add(image);

            let is_wall_puff = key.contains("wall_puff");
            let is_black_smoke = key.contains("black_smoke");
            let is_steam = key.contains("steam1");
            let is_fireball = key.contains("fexplo") || key.contains("eexplo");
            let alpha_mode = if is_wall_puff || is_black_smoke {
                AlphaMode::Add
            } else {
                match sprite.tex_format {
                    1 => AlphaMode::Add,       // SPR_ADDITIVE
                    3 => AlphaMode::Mask(0.5), // SPR_ALPHTEST
                    0 => AlphaMode::Opaque,    // SPR_NORMAL
                    _ => AlphaMode::Blend,     // SPR_INDEXALPHA (steam1, gas_puff_01)
                }
            };

            let base_color = if is_wall_puff {
                Color::srgba(0.30, 0.30, 0.30, 0.70)
            } else if is_black_smoke {
                Color::srgba(165.0 / 255.0, 165.0 / 255.0, 165.0 / 255.0, 140.0 / 255.0)
            } else if is_steam {
                Color::srgba(28.0 / 255.0, 28.0 / 255.0, 28.0 / 255.0, 1.0)
            } else if is_fireball {
                Color::srgba(1.0, 1.0, 1.0, 180.0 / 255.0)
            } else {
                Color::WHITE
            };

            let mat = StandardMaterial {
                base_color,
                base_color_texture: Some(img_handle),
                cull_mode: None,
                unlit: true,
                alpha_mode,
                ..default()
            };
            mat_handles.push(materials.add(mat));
        }

        let asset = SpriteAsset {
            materials: mat_handles,
            width: sprite.max_width,
            height: sprite.max_height,
            tex_format: sprite.tex_format,
        };

        self.sprites.insert(key, asset.clone());
        Some(asset)
    }

    /// Loads or retrieves a bullet decal texture from `decals.wad`.
    pub fn get_or_load_decal(
        &mut self,
        decal_name: &str,
        search_paths: &GameSearchPaths,
        images: &mut ResMut<Assets<Image>>,
        materials: &mut ResMut<Assets<StandardMaterial>>,
    ) -> Option<Handle<StandardMaterial>> {
        let key = decal_name.to_lowercase();
        if let Some(cached) = self.decals.get(&key) {
            return Some(cached.clone());
        }

        if self.decals_wad_cache.is_none()
            && let Some(wad_path) = resolve_file_path("decals.wad", search_paths)
            && let Ok(bytes) = fs::read(&wad_path)
        {
            self.decals_wad_cache = Some(bytes);
        }

        let wad_bytes = self.decals_wad_cache.as_ref()?;
        let wad = Wad3Decoder.decode(wad_bytes).ok()?;
        let entry = wad.find_entry(decal_name)?;
        let tex_desc = wad.unpack_miptex(entry).ok()?;

        let image = Image::new(
            Extent3d {
                width: tex_desc.width,
                height: tex_desc.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            tex_desc.mips.into_iter().next()?.data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        let img_handle = images.add(image);

        let mat = StandardMaterial {
            base_color_texture: Some(img_handle),
            cull_mode: None,
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            depth_bias: 1000.0,
            ..default()
        };
        let mat_handle = materials.add(mat);
        self.decals.insert(key, mat_handle.clone());
        Some(mat_handle)
    }
}

/// Default search directories for resolving game assets.
const DEFAULT_ROOTS: &[&str] = &["cstrike", "valve", "assets"];

pub fn resolve_file_path(relative_path: &str, search_paths: &GameSearchPaths) -> Option<PathBuf> {
    let clean = relative_path.replace('\\', "/");
    let rel = clean.strip_prefix('/').unwrap_or(&clean);

    for base_dir in &search_paths.dirs {
        let candidate = base_dir.join(rel);
        if candidate.exists() {
            return Some(candidate);
        }
    }

    for root in DEFAULT_ROOTS {
        let candidate = Path::new(root).join(rel);
        if candidate.exists() {
            return Some(candidate);
        }
    }

    None
}
