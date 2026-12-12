#![allow(clippy::cast_lossless, clippy::uninlined_format_args)]

//! GoldSrcHub Empirical Scoreboard Benchmark:
//! 1. Hardware capabilities (`silicon_kit::CpuCaps`)
//! 2. `DecalSoABatch` 512-slot ring update + in-place `Mesh` sync (with `dhat` 0-alloc check)
//! 3. CPU PVS (`visdata`) + Frustum AABB culling throughput (with `dhat` 0-alloc check)
//! 4. Headless Bevy 1,000-frame ECS simulation throughput

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

use std::time::Instant;

use bevy::prelude::*;
use goldsrchub_app::camera::FrustumPlanes;
use goldsrchub_app::level::BspPvsResource;
use goldsrchub_app::sprite::{DecalSoABatch, ImpactDecalKind};

fn bench_decal_soa_512() -> (f64, u64) {
    let mut batch = DecalSoABatch::new();
    let mut mesh = batch.create_preallocated_mesh();

    // Warmup 512 slots once
    for i in 0..512 {
        batch.push_quad(
            Vec3::new(i as f32 * 4.0, 16.0, 0.0),
            Vec3::Z,
            16.0,
            ImpactDecalKind::BulletShot,
            0,
            60.0,
        );
    }
    batch.sync_mesh_in_place(&mut mesh);

    // Measure hot-path 512-slot update + in-place mesh sync with dhat
    let before = dhat::HeapStats::get();
    let start = Instant::now();
    let rounds = 200;
    for r in 0..rounds {
        for i in 0..512 {
            batch.push_quad(
                Vec3::new((i + r) as f32, 32.0, -16.0),
                Vec3::Z,
                16.0,
                ImpactDecalKind::BulletShot,
                0,
                60.0,
            );
        }
        std::hint::black_box(batch.sync_mesh_in_place(&mut mesh));
    }
    let elapsed = start.elapsed();
    let after = dhat::HeapStats::get();

    let alloc_bytes = after.total_bytes - before.total_bytes;
    let ns_per_512_batch = elapsed.as_secs_f64() * 1e9 / (rounds as f64);
    (ns_per_512_batch, alloc_bytes)
}

fn bench_frustum_pvs_cull() -> (f64, u64) {
    let frustum = FrustumPlanes::from_camera(
        Vec3::new(0.0, 64.0, 0.0),
        Vec3::NEG_Z,
        Vec3::X,
        Vec3::Y,
        74.0f32.to_radians(),
        16.0 / 9.0,
        1.0,
        20000.0,
    );

    let mut pvs = BspPvsResource {
        planes: vec![([0.0, 0.0, 1.0], 0.0)],
        nodes: vec![(0, [-2, -3])],
        leaf_vis_offsets: vec![-1, 0, 0],
        visdata: vec![0b111],
        num_leafs: 3,
        submodel_bounds_bevy: std::collections::HashMap::default(),
    };
    pvs.submodel_bounds_bevy
        .insert("*1".to_string(), (Vec3::splat(-32.0), Vec3::splat(32.0)));

    let mut pvs_bits = Vec::with_capacity(8);
    pvs.decompress_pvs(1, &mut pvs_bits);

    let aabbs: Vec<(Vec3, Vec3)> = (0..1024)
        .map(|i| {
            let x = ((i % 32) as f32 - 16.0) * 64.0;
            let z = -((i / 32) as f32) * 64.0;
            (
                Vec3::new(x - 16.0, 0.0, z - 16.0),
                Vec3::new(x + 16.0, 64.0, z + 16.0),
            )
        })
        .collect();

    let before = dhat::HeapStats::get();
    let start = Instant::now();
    let rounds = 1_000;
    let mut visible_acc = 0usize;
    for _ in 0..rounds {
        let leaf = pvs.point_leaf([0.0, 0.0, 64.0]);
        let has_pvs = pvs.decompress_pvs(leaf, &mut pvs_bits);
        for &(bmin, bmax) in &aabbs {
            if frustum.intersects_aabb(bmin, bmax)
                && (!has_pvs || pvs.is_aabb_visible_in_pvs(&pvs_bits, bmin, bmax))
            {
                visible_acc += 1;
            }
        }
    }
    std::hint::black_box(visible_acc);
    let elapsed = start.elapsed();
    let after = dhat::HeapStats::get();

    let alloc_bytes = after.total_bytes - before.total_bytes;
    let ns_per_1024_culls = elapsed.as_secs_f64() * 1e9 / (rounds as f64);
    (ns_per_1024_culls, alloc_bytes)
}

fn bench_headless_bevy_1000_frames() -> f64 {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<bevy::render::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<AudioSource>>()
        .init_resource::<Assets<Font>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
        .add_event::<bevy::input::mouse::MouseWheel>()
        .init_resource::<goldsrchub_app::audio::GameSearchPaths>()
        .init_resource::<goldsrchub_app::audio::GoldSrcAudioBank>()
        .init_resource::<goldsrchub_app::player::CameraControlMode>()
        .init_resource::<goldsrchub_app::player::CameraPerspective>()
        .init_resource::<goldsrchub_app::player::LevelCollisionResource>()
        .add_plugins((
            goldsrchub_app::cvar::CvarPlugin,
            goldsrchub_app::player::PlayerPlugin,
            goldsrchub_app::studio::StudioModelPlugin,
            goldsrchub_app::entity::EntityRuntimePlugin,
            goldsrchub_app::sprite::SpritePlugin,
            goldsrchub_app::combat::CombatPlugin,
            goldsrchub_app::hud::HudPlugin,
        ));

    // Warmup 10 frames
    for _ in 0..10 {
        app.update();
    }

    let start = Instant::now();
    for _ in 0..1_000 {
        app.update();
    }
    let elapsed = start.elapsed();
    elapsed.as_secs_f64() * 1e3 / 1_000.0
}

fn main() {
    let _profiler = dhat::Profiler::builder().testing().build();

    let caps = silicon_kit::CpuCaps::detect();
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);

    println!("================================================================================");
    println!("              GOLDSRCHUB EMPIRICAL PERFORMANCE SCOREBOARD                       ");
    println!("================================================================================");
    println!(
        "Hardware: {} logical threads | AVX2={} | F16C={} | SSE4.2={} | CacheLine=64B",
        threads,
        caps.has_avx2(),
        caps.has_f16c(),
        caps.has_sse42()
    );

    let (decal_ns, decal_alloc) = bench_decal_soa_512();
    let decal_us = decal_ns / 1e3;
    let decal_fps_ceil = 1e9 / decal_ns.max(1.0);
    println!(
        "1. DecalSoABatch (512-slot ring + 2048v Mesh sync): {:8.2} us/batch | dhat alloc: {} B | Ceiling: {:.0} batches/s",
        decal_us, decal_alloc, decal_fps_ceil
    );

    let (cull_ns, cull_alloc) = bench_frustum_pvs_cull();
    let cull_us = cull_ns / 1e3;
    let cull_fps_ceil = 1e9 / cull_ns.max(1.0);
    println!(
        "2. Frustum + PVS Cull (1,024 AABBs/frame):          {:8.2} us/frame | dhat alloc: {} B | Ceiling: {:.0} frames/s",
        cull_us, cull_alloc, cull_fps_ceil
    );

    let ms_per_frame = bench_headless_bevy_1000_frames();
    let sim_fps = 1_000.0 / ms_per_frame.max(1e-6);
    println!(
        "3. Headless Bevy ECS 1,000-Frame Simulation:        {:8.4} ms/frame | Throughput: {:.0} FPS",
        ms_per_frame, sim_fps
    );
    println!("================================================================================");
}
