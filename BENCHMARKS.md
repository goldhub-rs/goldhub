# GoldSrcHub Empirical Benchmarks & Performance Scoreboard

## Hardware & Cache Specifications

Measured via `silicon_kit::CpuCaps::detect()` and `std::thread::available_parallelism()`:

- **Logical Threads**: 16
- **SIMD / ISA Capabilities**: `AVX2 = true`, `F16C = true`, `SSE4.2 = true`
- **Cache Line Geometry**: 64 bytes (`stitch_data_layout::CacheAligned`, `#[repr(C, align(64))]`)

---

## 1. Runtime Rendering & Simulation Scoreboard (`hub_scoreboard`)

| Subsystem / Workload | Measured Latency | `dhat` Heap Alloc | Throughput / FPS Ceiling |
| --- | --- | --- | --- |
| **`DecalSoABatch` (512-slot SoA ring + 2048-vert `Mesh` sync)** | **19.88 µs / batch** | **0 B** | **50,306 batches/s** (25.75M decals/s) |
| **CPU Frustum + BSP PVS (`visdata`) Cull (1,024 AABBs/frame)** | **11.44 µs / frame** | **0 B** | **87,418 frames/s** (89.5M AABBs/s) |
| **Headless Bevy ECS 1,000-Frame Gameplay Simulation** | **0.4533 ms / frame** | — | **2,206 FPS** |

### Memory & Bandwidth Analysis

- **`DecalSoABatch`**: Pre-allocates 512 slots (`2,048` vertices × `32 B` = `64 KiB` vertex staging, `3,072` `u16` indices = `6 KiB`) with `odd_int::U14` packed slot metadata and `CacheAligned` SoA arrays. At `19.88 µs` per full 512-slot batch sync, effective in-place vertex staging bandwidth is **~3.22 GB/s** with **0 ECS entity spawns/despawns** and **0 heap allocations**.
- **CPU PVS + Frustum Culling**: Extracts 6 inward-facing frustum planes and decompresses GoldSrc RLE `visdata` into a reusable `Vec<u64>` bitset (`0 B` per-frame allocation after warmup), culling `BspSubmodelMesh` and `WorldStudioEntity` props in **11.44 µs** for 1,024 AABBs (~11.17 ns/AABB).
- **Studio Skeletal Animation (`studio/animation.rs`)**: Eliminates per-frame `Vec` and `String` allocations via `Local<StudioAnimScratch>` and dispatches across `ComputeTaskPool` when active animated entities `>= 8`.
- **Async Map Transpile (`level/mod.rs`)**: Offloads BSP/WAD/Lightmap/Collision loading and BLAKE3 `FlatCache` keying onto `AsyncComputeTaskPool` (`PendingAsyncLevelLoad`), preventing main-thread frame hitches.

---

## 2. Asset Loading: Cold Legacy vs Warm `Mmap` FlatFormats (`comparative_asset_bench`)

Auto-primed synthetic/cached `.ghbsp`, `.ghmdl`, `.ghwav` assets in `%TEMP%\goldhub_bench_cache`:

| Asset Pipeline | Cold Legacy | Warm `Mmap` Zero-Copy | Speedup |
| --- | --- | --- | --- |
| **Map (`synthetic_bsp30.bsp` vs `de_dust2.ghbsp`, 8 KB)** | 429.0 ns / op | **6.4 ns / op** | **66.9x** |
| **Model (`128v heap` vs `v_ak47.ghmdl`, 2 KB)** | 90.2 ns / op | **6.6 ns / op** | **13.8x** |
| **Audio (`Birds1_synthetic.wav` vs `Birds1.ghwav`, 4 KB)** | 117.2 ns / op | **4.56 ns / op** | **25.7x** |

---

## 3. Reproducible Benchmark Commands

```powershell
# Run the empirical scoreboard (includes dhat 0-alloc verification + 1,000-frame Bevy simulation)
cargo bench -p goldsrchub-app --bench hub_scoreboard -j 2

# Run the Cold Legacy vs Warm Mmap comparative asset benchmark
cargo bench -p goldsrchub-app --bench comparative_asset_bench -j 2

# Optional CLI timing with hyperfine (if installed)
hyperfine --warmup 2 "cargo bench -p goldsrchub-app --bench hub_scoreboard -j 2"

# Optional Criterion quick-mode benchmarks (workspace-wide)
cargo bench --workspace -j 2 -- --quick
```
