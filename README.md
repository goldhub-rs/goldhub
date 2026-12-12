# GoldSrcHub.rs

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-blue.svg)](Cargo.toml)
[![Rust Edition](https://img.shields.io/badge/Rust-2024-orange.svg)](Cargo.toml)

> **Clean-Room Counter-Strike 1.6 Game Client, Authoritative Server & Hub built on [GoldSrc.rs](https://github.com/goldsrc-rs/GoldSrc.rs) and Bevy ECS**

GoldSrcHub.rs delivers a 1:1 Counter-Strike 1.6 gameplay, HUD, and VGUI2 desktop experience powered by the modular **GoldSrc.rs** engine crates (`goldsrc-formats`, `goldsrc-vfs`, `goldsrc-engine-physics`, `goldsrc-engine-audio`, `goldsrc-engine-net`, `goldsrc-engine`).

---

## Core Capabilities

- **Authoritative CS 1.6 Server (`goldsrc-server-cstrike`)**: Single source of truth for round lifecycle (`machine-core` FSM), C4 plant/defuse/detonation timers, ReGameDLL-accurate team auto-assign & Spectator mode, economy validation, and world brush entities over lock-free `wire-ring` IPC.
- **Canonical Game Rules & 30-Weapon Balance (`goldsrc-game-cstrike`)**: `no_std`-compatible weapon definitions, recoil kickback, spread, hitboxes, economy, and localization.
- **Zero-Allocation Hot Paths**: Persistent `CachedWorldCollision` resource rebuilt strictly on map load with preallocated entity scratch buffers.
- **Authentic CS 1.6 HUD & VGUI2 (`goldsrchub-hud`, `goldsrchub-vgui2`)**: Additive sprite HUD, radar, circular widescreen sniper scope, draggable/6px-resizable VGUI2 windows, Developer Console, Scoreboard, Team/Class Select, Options, Create Game, Server Browser, and Disconnected Main Menu (`BackgroundLayout.txt`).
- **Declarative Manifests (`goldhub-manifest`)**: TOML game packages and KDL input bindings (`manifests/cstrike/bindings.kdl`).

---

## Workspace Layout

| Crate | Layer | Description |
| --- | --- | --- |
| [`goldsrchub-app`](crates/goldsrchub-app) | Runtime | Bevy 0.15 interactive 3D viewport, player/weapon simulation, audio, and thin UI/HUD adapters. |
| [`goldsrchub-hud`](crates/goldsrchub-hud) | Presentation | CS 1.6 additive HUD sprites, radar, weapon/ammo/health/money indicators, and sniper scope mask. |
| [`goldsrchub-vgui2`](crates/goldsrchub-vgui2) | UI | VGUI2 window manager, Console, Scoreboard, Team/Class menus, Options, Create Game, and Server Browser. |
| [`goldsrc-server-cstrike`](crates/goldsrc-server-cstrike) | Server | Authoritative CS 1.6 server FSM (`machine-core`), C4 state, entities, and `wire-ring` transport. |
| [`goldsrc-game-cstrike`](crates/goldsrc-game-cstrike) | Game | Pure `no_std`-capable 30-weapon table, recoil/spread math, economy, hitboxes, and `GameRules`. |
| [`goldhub-manifest`](crates/goldhub-manifest) | Manifest | Declarative `game.toml` and `bindings.kdl` parser & validator. |

For deep technical architecture, state machines, memory layouts, and concurrency contracts, see [ARCHITECTURE.md](ARCHITECTURE.md).

---

## Quick Start

### Prerequisites

- Rust 1.88+ (Edition 2024)
- Local sibling workspace `../GoldSrc.rs` (and ecosystem crates configured in `Cargo.toml`)
- Optional environment variables for locating CS 1.6 assets:
  - `GOLDSRC_GAME_DIR`: path to Half-Life / Counter-Strike root directory
  - `GOLDSRC_BSP_PATH`: direct path to a `.bsp` map to load at startup

### Build, Lint & Test

```bash
# Run workspace tests
cargo test --workspace -j 2

# Run strict clippy lints
cargo clippy --workspace --all-targets -j 2 -- -D warnings

# Launch the desktop client (boots to Disconnected Main Menu unless a map path is passed)
cargo run -p goldsrchub-app -j 2
```

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
