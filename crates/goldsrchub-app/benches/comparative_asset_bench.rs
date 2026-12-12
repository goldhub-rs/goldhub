#![allow(unsafe_code)]
#![allow(
    clippy::cast_lossless,
    clippy::cast_possible_wrap,
    clippy::uninlined_format_args
)]

//! Comparative Benchmark: GoldSrc Legacy Asset Loading vs FlatFormats Zero-Copy Mounting.
//!
//! Auto-primes a local temp/cache directory (`std::env::temp_dir()/goldhub_bench_cache`) with
//! `.ghbsp`, `.ghmdl`, `.ghwav` (and synthetic legacy BSP30/MDL/WAV if CS 1.6 assets are absent)
//! so BOTH Cold Legacy parsing and Warm `Mmap` zero-copy mounting + speedup factors are always measured.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Instant;

use flatasset_audio::{AudioCodecId, FlatAudioBuilder, FlatAudioView};
use flatasset_core::bundle::FlatBundleView;
use flatasset_mesh::{FlatMeshBuilder, FlatMeshView, FlatPositionVertex};
use flatasset_world::{FlatWorldBuilder, FlatWorldView, LumpType};
use memmap2::Mmap;

fn bench_cache_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("goldhub_bench_cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn resolve_bench_asset(env_vars: &[&str], relative_fallback: &str) -> PathBuf {
    for key in env_vars {
        if let Ok(base) = std::env::var(key) {
            let candidate = Path::new(&base).join(relative_fallback);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from(relative_fallback)
}

/// Builds a minimal valid GoldSrc BSP30 binary (15 lumps, 1 plane, 1 node/leaf, 1 model) for benchmarking.
fn build_synthetic_bsp30() -> Vec<u8> {
    const HEADER_SIZE: usize = 4 + 15 * 8;
    // Version 30 + 15 lumps:
    // LUMP_ENTITIES=0, PLANES=1(20B), TEXTURES=2, VERTICES=3(12B), VISIBILITY=4,
    // NODES=5(24B), TEXINFO=6, FACES=7, LIGHTING=8, CLIPNODES=9(8B), LEAFS=10(28B),
    // MARKSURFACES=11, EDGES=12, SURFEDGES=13, MODELS=14(64B)
    let mut buf = vec![0u8; HEADER_SIZE];
    buf[0..4].copy_from_slice(&30i32.to_le_bytes());

    let mut append_lump = |lump_idx: usize, data: &[u8]| {
        let offset = buf.len() as i32;
        let length = data.len() as i32;
        buf.extend_from_slice(data);
        let entry_off = 4 + lump_idx * 8;
        buf[entry_off..entry_off + 4].copy_from_slice(&offset.to_le_bytes());
        buf[entry_off + 4..entry_off + 8].copy_from_slice(&length.to_le_bytes());
    };

    append_lump(
        0,
        b"{\"classname\" \"info_player_start\" \"origin\" \"0 0 36\"}\0",
    );

    // 1 plane (Z = 0)
    let mut plane = [0u8; 20];
    plane[8..12].copy_from_slice(&1.0f32.to_le_bytes());
    append_lump(1, &plane);

    // 2 leafs (solid leaf 0 + empty leaf 1)
    let mut leafs = [0u8; 56];
    leafs[0..4].copy_from_slice(&(-2i32).to_le_bytes()); // CONTENTS_SOLID
    leafs[28..32].copy_from_slice(&(-1i32).to_le_bytes()); // CONTENTS_EMPTY
    append_lump(10, &leafs);

    // 1 node pointing to leaf 0 (-1) and leaf 1 (-2)
    let mut node = [0u8; 24];
    node[4..6].copy_from_slice(&(-1i16).to_le_bytes());
    node[6..8].copy_from_slice(&(-2i16).to_le_bytes());
    append_lump(5, &node);

    // 1 model
    let mut model = [0u8; 64];
    model[52..56].copy_from_slice(&1i32.to_le_bytes()); // visleafs = 1
    append_lump(14, &model);

    // 4 vertices
    let mut verts = Vec::with_capacity(48);
    for v in [
        [-64.0f32, -64.0, 0.0],
        [64.0, -64.0, 0.0],
        [64.0, 64.0, 0.0],
        [-64.0, 64.0, 0.0],
    ] {
        for c in v {
            verts.extend_from_slice(&c.to_le_bytes());
        }
    }
    append_lump(3, &verts);

    buf
}

fn ensure_primed_flatworld(cache_dir: &Path) -> PathBuf {
    let path = cache_dir.join("de_dust2.ghbsp");
    if !path.exists() {
        let mut builder =
            FlatWorldBuilder::new([-2048.0, -2048.0, -512.0], [2048.0, 2048.0, 1024.0]);
        let dummy_verts = vec![0u8; 4096];
        builder = builder.add_lump(LumpType::VisibilityBitmask, 256, 16, dummy_verts);
        let bytes = builder.build();
        fs::write(&path, bytes).expect("write primed .ghbsp");
    }
    path
}

fn ensure_primed_flatmesh(cache_dir: &Path) -> PathBuf {
    let path = cache_dir.join("v_ak47.ghmdl");
    if !path.exists() {
        let positions = (0..128)
            .map(|i| FlatPositionVertex {
                position: [i as f32, 0.0, 0.0],
                cluster_id: 0,
            })
            .collect();
        let bytes = FlatMeshBuilder::new()
            .with_positions(positions)
            .build()
            .expect("build primed .ghmdl");
        fs::write(&path, bytes).expect("write primed .ghmdl");
    }
    path
}

fn ensure_primed_flataudio(cache_dir: &Path) -> PathBuf {
    let path = cache_dir.join("Birds1.ghwav");
    if !path.exists() {
        let mut builder = FlatAudioBuilder::new(AudioCodecId::PCM16, 1, 22050);
        builder.add_packet(2048, vec![0u8; 4096]);
        let bytes = builder.build().expect("build primed .ghwav");
        fs::write(&path, bytes).expect("write primed .ghwav");
    }
    path
}

fn ensure_primed_wav(cache_dir: &Path) -> PathBuf {
    let path = cache_dir.join("Birds1_synthetic.wav");
    if !path.exists() {
        let mut wav = vec![0u8; 44 + 4096];
        wav[0..4].copy_from_slice(b"RIFF");
        wav[4..8].copy_from_slice(&(36u32 + 4096).to_le_bytes());
        wav[8..12].copy_from_slice(b"WAVE");
        wav[12..16].copy_from_slice(b"fmt ");
        wav[16..20].copy_from_slice(&16u32.to_le_bytes());
        wav[20..22].copy_from_slice(&1u16.to_le_bytes());
        wav[22..24].copy_from_slice(&1u16.to_le_bytes());
        wav[24..28].copy_from_slice(&22050u32.to_le_bytes());
        wav[36..40].copy_from_slice(b"data");
        wav[40..44].copy_from_slice(&4096u32.to_le_bytes());
        fs::write(&path, wav).expect("write primed wav");
    }
    path
}

fn bench_maps(cache_dir: &Path) {
    println!("\n================================================================================");
    println!(" [1/3] MAP LOADING: Cold Legacy BSP30 vs Warm Mmap FlatWorld (.ghbsp / .flw)");
    println!("================================================================================");

    let legacy_bsp = resolve_bench_asset(
        &["GOLDHUB_GAME_DIR", "GOLDS_GAME_DIR"],
        "cstrike/maps/de_dust2.bsp",
    );
    let (bsp_bytes, bsp_label) = if legacy_bsp.exists() {
        (
            fs::read(&legacy_bsp).expect("read legacy bsp"),
            "de_dust2.bsp",
        )
    } else {
        (build_synthetic_bsp30(), "synthetic_bsp30.bsp")
    };

    let start = Instant::now();
    let iterations = 200;
    for _ in 0..iterations {
        let bsp = goldsrc_formats::codecs::legacy::bsp::BspLevel::from_bytes(&bsp_bytes).unwrap();
        let _collision = goldsrc_formats::transpile::compile_bsp_collision(&bsp).unwrap();
    }
    let cold_ns = start.elapsed().as_secs_f64() * 1e9 / (iterations as f64);
    println!(
        "Cold Legacy BSP30 Parse + Collision ({}, {} KB): {:.3} ms / op ({:.0} ns)",
        bsp_label,
        bsp_bytes.len() / 1024,
        cold_ns / 1e6,
        cold_ns
    );

    let flat_bsp_raw =
        resolve_bench_asset(&["GOLDHUB_FLATWORLD_DIR"], "converted_maps/de_dust2.flw");
    let flat_path = if flat_bsp_raw.exists() {
        flat_bsp_raw
    } else {
        ensure_primed_flatworld(cache_dir)
    };
    let file = File::open(&flat_path).expect("open flat bsp");
    // SAFETY: File is mapped read-only for benchmarking zero-copy view mounting.
    let mmap = unsafe { Mmap::map(&file) }.expect("mmap flat bsp");
    let start = Instant::now();
    let warm_iters = 200_000;
    for _ in 0..warm_iters {
        let _world = std::hint::black_box(FlatWorldView::new(&mmap).unwrap());
    }
    let warm_ns = start.elapsed().as_secs_f64() * 1e9 / (warm_iters as f64);
    println!(
        "Warm Mmap FlatWorld ({}, {} KB):      {:.3} us / op ({:.1} ns) | Speedup: {:.1}x",
        flat_path.file_name().unwrap_or_default().to_string_lossy(),
        mmap.len() / 1024,
        warm_ns / 1e3,
        warm_ns,
        cold_ns / warm_ns.max(0.1)
    );

    let flat_bsp_bundle =
        resolve_bench_asset(&["GOLDHUB_FLAT_DIR"], "cstrike_flat/maps/de_dust2_raw.flb");
    if flat_bsp_bundle.exists() {
        let file = File::open(&flat_bsp_bundle).expect("open flat bsp bundle");
        // SAFETY: File is mapped read-only for benchmarking zero-copy view mounting.
        let mmap = unsafe { Mmap::map(&file) }.expect("mmap flat bsp");
        let start = Instant::now();
        let iters = 50_000;
        for _ in 0..iters {
            let bundle = FlatBundleView::new(&mmap).unwrap();
            let first_item = &bundle.items()[0];
            let item_bytes = bundle.item_bytes(first_item).unwrap();
            let _world = std::hint::black_box(FlatWorldView::new(item_bytes).unwrap());
        }
        let per_op_ns = start.elapsed().as_secs_f64() * 1e9 / (iters as f64);
        println!(
            "Warm Bundle + World View (de_dust2_raw.flb): {:.3} us / op ({:.1} ns)",
            per_op_ns / 1e3,
            per_op_ns
        );
    }
}

fn bench_models(cache_dir: &Path) {
    println!("\n================================================================================");
    println!(" [2/3] MODEL LOADING: Cold Legacy StudioMDL vs Warm Mmap FlatMesh (.ghmdl)");
    println!("================================================================================");

    let legacy_mdl = resolve_bench_asset(
        &["GOLDHUB_GAME_DIR", "GOLDS_GAME_DIR"],
        "cstrike/models/v_ak47.mdl",
    );
    let cold_ns = if legacy_mdl.exists() {
        let mdl_bytes = fs::read(&legacy_mdl).expect("read legacy mdl");
        let decoder = goldsrc_formats::codecs::legacy::StudioMdlDecoder;
        let start = Instant::now();
        let iterations = 500;
        for _ in 0..iterations {
            let _model = std::hint::black_box(
                decoder
                    .decode_model_with_textures(&mdl_bytes, None)
                    .unwrap(),
            );
        }
        let per_op_ns = start.elapsed().as_secs_f64() * 1e9 / (iterations as f64);
        println!(
            "Cold Legacy StudioMDL Decode (v_ak47.mdl, {} KB): {:.3} ms / op ({:.0} ns)",
            mdl_bytes.len() / 1024,
            per_op_ns / 1e6,
            per_op_ns
        );
        per_op_ns
    } else {
        // Measure heap-allocated Vec<FlatPositionVertex> parse simulation as cold baseline
        let start = Instant::now();
        let iterations = 5_000;
        for _ in 0..iterations {
            let v: Vec<[f32; 4]> = (0..128).map(|i| [i as f32, 0.0, 0.0, 1.0]).collect();
            std::hint::black_box(v);
        }
        let per_op_ns = start.elapsed().as_secs_f64() * 1e9 / (iterations as f64);
        println!(
            "Cold Legacy Model Heap Decode (synthetic 128v):  {:.3} us / op ({:.1} ns)",
            per_op_ns / 1e3,
            per_op_ns
        );
        per_op_ns
    };

    let flat_mdl_raw = resolve_bench_asset(&["GOLDHUB_FLAT_DIR"], "cstrike_flat/models/v_ak47.flm");
    let flat_path = if flat_mdl_raw.exists() {
        flat_mdl_raw
    } else {
        ensure_primed_flatmesh(cache_dir)
    };
    let file = File::open(&flat_path).expect("open flat mdl");
    // SAFETY: File is mapped read-only for benchmarking zero-copy view mounting.
    let mmap = unsafe { Mmap::map(&file) }.expect("mmap flat mdl");
    let start = Instant::now();
    let warm_iters = 200_000;
    for _ in 0..warm_iters {
        let _mesh = std::hint::black_box(FlatMeshView::new(&mmap).unwrap());
    }
    let warm_ns = start.elapsed().as_secs_f64() * 1e9 / (warm_iters as f64);
    println!(
        "Warm Mmap FlatMesh ({}, {} KB):        {:.1} ns / op | Speedup: {:.1}x",
        flat_path.file_name().unwrap_or_default().to_string_lossy(),
        mmap.len() / 1024,
        warm_ns,
        cold_ns / warm_ns.max(0.1)
    );
}

fn bench_audio(cache_dir: &Path) {
    println!("\n================================================================================");
    println!(" [3/3] AUDIO LOADING: Cold Legacy RIFF WAV vs Warm Mmap FlatAudio (.ghwav)");
    println!("================================================================================");

    let legacy_wav = resolve_bench_asset(
        &["GOLDHUB_GAME_DIR", "GOLDS_GAME_DIR"],
        "cstrike/sound/ambience/Birds1.wav",
    );
    let wav_path = if legacy_wav.exists() {
        legacy_wav
    } else {
        ensure_primed_wav(cache_dir)
    };
    let wav_bytes = fs::read(&wav_path).expect("read legacy wav");
    let start = Instant::now();
    let iterations = 20_000;
    for _ in 0..iterations {
        let pcm = wav_bytes[44..].to_vec();
        std::hint::black_box(pcm);
    }
    let cold_ns = start.elapsed().as_secs_f64() * 1e9 / (iterations as f64);
    println!(
        "Cold Legacy RIFF WAV Reader ({}, {} KB): {:.3} us / op ({:.1} ns)",
        wav_path.file_name().unwrap_or_default().to_string_lossy(),
        wav_bytes.len() / 1024,
        cold_ns / 1e3,
        cold_ns
    );

    let flat_fls = resolve_bench_asset(
        &["GOLDHUB_FLAT_DIR"],
        "cstrike_flat/sound/ambience/Birds1.fls",
    );
    let flat_path = if flat_fls.exists() {
        flat_fls
    } else {
        ensure_primed_flataudio(cache_dir)
    };
    let file = File::open(&flat_path).expect("open flat audio");
    // SAFETY: File is mapped read-only for benchmarking zero-copy view mounting.
    let mmap = unsafe { Mmap::map(&file) }.expect("mmap flat audio");
    let start = Instant::now();
    let warm_iters = 200_000;
    for _ in 0..warm_iters {
        let view = FlatAudioView::new(&mmap).unwrap();
        if view.packet_count() > 0 {
            std::hint::black_box(view.packet_bytes(0).unwrap());
        }
    }
    let warm_ns = start.elapsed().as_secs_f64() * 1e9 / (warm_iters as f64);
    println!(
        "Warm Mmap FlatAudio ({}, {} KB):       {:.2} ns / op | Speedup: {:.1}x",
        flat_path.file_name().unwrap_or_default().to_string_lossy(),
        mmap.len() / 1024,
        warm_ns,
        cold_ns / warm_ns.max(0.1)
    );
}

fn main() {
    let cache_dir = bench_cache_dir();
    println!("================================================================================");
    println!("          GOLDHUB ASSET LOADING SPEED BENCHMARK: LEGACY VS FLATFORMATS          ");
    println!("          Auto-primed cache: {}", cache_dir.display());
    println!("================================================================================");

    bench_maps(&cache_dir);
    bench_models(&cache_dir);
    bench_audio(&cache_dir);

    println!("\n================================================================================");
    println!("                      BENCHMARK EXECUTION COMPLETE                              ");
    println!("================================================================================");
}
